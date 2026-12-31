cosmic-terminal = COSMIC Terminal
comment = Terminal emulator for the COSMIC desktop
app-name = Termora
app-description = Terminal with SSH sessions, SFTP, tunnels and broadcast
menu-about-app = About Termora…
keywords = Command;Shell;Terminal;CLI;SSH;SFTP;
new-terminal = New terminal

# Context Pages

## About
repository = Repository
support = Support
about-changes = What’s new
about-author = Author on GitHub
about-upstream = Based on COSMIC Terminal

## Color schemes
color-schemes = Color schemes
rename = Rename
export = Export
delete = Delete
import = Import
import-errors = Import errors

## Profiles
profiles = Profiles
name = Name
command-line = Command line
tab-title = Tab title
tab-title-description = Override the default tab title
add-profile = Add profile
new-profile = New profile
make-default = Make default
working-directory = Working directory
hold = Hold
remain-open = Remain open after child process exits.

## Settings
settings = Settings

### Appearance
theme = Theme
match-desktop = Match desktop
dark = Dark
light = Light
syntax-dark = Color scheme dark
syntax-light = Color scheme light
default-zoom-step = Zoom steps
transparency = Background transparency
transparency-description = Shows what is behind the window through the terminal background. At 0%, the background is solid. Text is unchanged.
blur = Blur the background
blur-description = Blurs what shows behind the window. Easier to notice from 40% transparency. The strength is set by the desktop.
blur-unsupported = Your desktop does not offer blur for windows.

### Font
font = Font
advanced-font-settings = Advanced font settings
default-font = Font
default-font-size = Font size
default-font-stretch = Font stretch
default-font-weight = Normal font weight
default-dim-font-weight = Dim font weight
default-bold-font-weight = Bold font weight
use-bright-bold = Make bold text brighter

### Splits
splits = Splits
focus-follow-mouse = Typing focus follows mouse
show-pane-borders = Show split borders

### Advanced
show-headerbar = Show header
hide-headerbar = Hide header
show-header-description = When hidden, show it again from the right-click menu.
tab-new-inherit-working-directory = New tabs inherit the directory
tab-new-inherit-working-directory-description = Opens new local terminals in the active terminal's directory.

### Keyboard shortcuts
add-another-keybinding = Add another keybinding
cancel = Cancel
close-window = Close window
copy-or-sigint = Copy or SIGINT
disable = Disable
focus-pane-down = Focus pane down
focus-pane-left = Focus pane left
focus-pane-right = Focus pane right
focus-pane-up = Focus pane up
menu-keyboard-shortcuts = Keyboard shortcuts...
no-shortcuts = No shortcuts
password-manager = Password manager
paste-primary = Paste primary
replace = Replace
reset-to-default = Reset to default
shortcut-capture-hint = Press the key combination. Esc cancels.
shortcut-group-clipboard = Clipboard
shortcut-group-other = Other
shortcut-group-tabs = Tabs
shortcut-group-window = Window
shortcut-group-zoom = Zoom
shortcut-replace-body = { $binding } is already assigned to { $existing }. Replace it with { $new_action }?
shortcut-replace-title = Replace shortcut?
tab-activate = Activate tab { $number }
toggle-fullscreen = Toggle fullscreen

# Find
find-placeholder = Find...
find-previous = Find previous
find-next = Find next

# Menu

## File
file = File
new-tab = New tab
new-window = New window
profile = Profile
menu-profiles = Manage profiles…
show-sessions = Show sessions panel
hide-sessions = Hide sessions panel
show-broadcast = Show SSH broadcast
hide-broadcast = Hide SSH broadcast
duplicate-tab = Duplicate tab
rename-tab = Rename tab…
rename-tab-title = Rename tab
rename-tab-name = Tab name
rename-tab-hint = Leave it empty to use the automatic title.
close-tab = Close tab
quit = Quit

## Edit
edit = Edit
copy = Copy
paste = Paste
select-all = Select all
find = Find
clear-scrollback = Clear scrollback

## Open
open-link = Open Link
copy-link = Copy Link

## View
view = View
zoom-in = Larger text
zoom-reset = Default text size
zoom-out = Smaller text
next-tab = Next tab
previous-tab = Previous tab
move-tab-left = Move tab left
move-tab-right = Move tab right
split-horizontal = Split horizontal
split-vertical = Split vertical
pane-toggle-maximize = Maximize or restore pane
menu-color-schemes = Color schemes...
menu-settings = Settings...
menu-about = About COSMIC Terminal...

# Password Manager
menu-password-manager = Passwords...
passwords-title = Passwords
add-password = Add Password
password-input = Password
password-input-description = Description

## Sessions
save = Save
focus-panel = Switch keyboard focus between terminal and panel
row-actions = Actions
toggle-sessions = Show/hide sessions panel
toggle-sidebar = Show/hide side bar
hide-sidebar = Hide side bar
show-sidebar = Show side bar
sessions-title = Sessions
sessions-create-session = New session
sessions-create-folder = New folder
sessions-new-session = + Session
sessions-new-folder = + Folder
sessions-search = Search sessions…
sessions-loading = Loading…
sessions-empty = No sessions yet. Use “+ Session” to create one.
sessions-no-match = No sessions match.
sessions-favorites = FAVORITES
sessions-recent = RECENT
sessions-all = ALL SESSIONS
sessions-open = Open in new tab
sessions-open-all = Open all in tabs
sessions-edit = Edit…
sessions-edit-session = Edit session
sessions-edit-folder = Edit folder
sessions-duplicate = Duplicate
sessions-delete = Delete
sessions-favorite = Favorite
sessions-unfavorite = Remove from favorites
sessions-name = Name
sessions-description = Description
sessions-directory = Working directory
sessions-folder = Folder
sessions-top-level = (Top level)
sessions-delete-session-body = Delete the session “{ $name }”? This cannot be undone.
sessions-delete-folder-body = Delete the folder “{ $name }” and { $count ->
    [one] its 1 session
   *[other] its { $count } sessions
}? This cannot be undone.
sessions-protocol = Connection type
sessions-auth = Authentication
sessions-auth-auto = Automatic (agent, keys, password)
sessions-auth-key = Public key only
sessions-auth-password = Password only
sessions-keepalive = Keepalive interval, seconds (optional)
sessions-timeout = Connect timeout, seconds (optional)
sessions-secret-unavailable = Secure storage is not available in this build
sessions-secret-invalid = The secret cannot contain line breaks
sessions-number-invalid = { $field }: enter a whole number
ssh-reconnect = Reconnect
toggle-broadcast = Broadcast to SSH terminals
tunnels-title = SSH tunnels
tunnels-stopped = Stopped
tunnels-starting = Starting…
tunnels-running = Active
tunnels-stopping = Stopping…
tunnels-lost = Connection lost
tunnels-lost-summary = The tunnel connection ended unexpectedly.
tunnels-failed = Failed
tunnels-ended = The tunnel connection ended
tunnels-exit-error = ssh exited with an error
tunnels-summary-changing = { $count } changing
tunnels-reconnect = Reconnect
tunnels-unmanaged = The OpenSSH configuration has forwardings or options Termora does not manage. Review the SSH configuration before starting these tunnels.
tunnels-start-timeout = The forwardings were not confirmed in time. The SSH process was stopped.
tunnel-side-local = listens here
tunnel-side-remote = on the server
tunnels-exposed-short = Exposed to the network
tunnels-tree-marker = { $count ->
        [one] Active tunnels: 1 forwarding
       *[other] Active tunnels: { $count } forwardings
    }
tunnels-socks-exposed = This proxy may be reachable from other devices on the network, without authentication of its own.
tunnels-remote-requested = Requested listen address: { $address }. The actual exposure depends on the SSH server configuration.
tunnels-form-back = Back to the list
tunnels-start = Start tunnels
tunnels-stop = Stop tunnels
tunnels-cancel = Cancel start
tunnels-retry = Try again
tunnels-manage = Manage tunnels
tunnels-edit = Edit tunnels
tunnels-copy-config = Copy configuration
tunnels-details = Technical details
tunnels-details-hide = Hide technical details
tunnels-copy-details = Copy details
tunnels-add = Add tunnel
tunnels-search = Search tunnels…
tunnels-summary = { $running } active · { $stopped } stopped · { $failed } failed
tunnels-count = { $count ->
        [one] 1 forwarding
       *[other] { $count } forwardings
    }
tunnels-empty-title = No tunnels configured
tunnels-empty-body = Set up SSH forwardings to reach local or remote services securely.
tunnels-no-match-title = No tunnels found
tunnels-no-match-body = Try another session, address or port.
tunnels-clear-search = Clear search
tunnels-pick-session = Choose the SSH session for the new tunnel:
tunnels-exposed-warning = This forwarding may be reachable from other devices on the network.
tunnels-socks-open = Other devices could use the proxy, which has no authentication of its own.
tunnels-exposed-title = Start tunnels exposed to the network?
tunnels-exposed-risk = These forwardings do not listen on loopback only: other devices on the network can connect to them while they run.
tunnels-remote-unverified = Remote forwardings: the SSH server decides where they listen. With GatewayPorts enabled even a loopback request may be reachable from the server's network, and that cannot be checked from here.
tunnels-delete-running = The active SSH tunnels of this session will be stopped.
tunnels-edit-running = This session's tunnels are active. Stop them before changing the configuration.
tunnels-stop-and-save = Stop tunnels and save
tunnels-forwardings = Port forwardings
tunnels-forwardings-help = Configure the tunnels of this session.
tunnels-none = No tunnels configured.
tunnels-group-note = This session's forwardings start and stop together.
tunnels-edit-one = Edit tunnel
tunnels-remove-one = Remove from configuration
tunnels-legacy = The saved configuration could not be read by the editor and is kept as is: { $text }
tunnels-legacy-discard = Discard and configure again
tunnels-form-add = Add SSH tunnel
tunnels-form-edit = Edit SSH tunnel
tunnels-form-apply = Apply
tunnels-form-kind = Forwarding type
tunnels-form-address = Listen address
tunnels-form-host = Destination host
tunnels-form-saved-as = Generated configuration
tunnels-loopback-local = Listens on this computer only.
tunnels-gateway-ports = The actual exposure depends on the server's GatewayPorts policy.
tunnels-socks-no-auth = The SOCKS proxy has no authentication of its own.
history-title = History
history-empty = No connections recorded yet.
history-clear = Clear history
history-closed = Closed
history-failed = Failed
history-lost = Connection lost
history-cancelled = Cancelled
workspaces-title = Workspaces
workspaces-help = A workspace reopens, in order, the saved sessions open in tabs now. Splits and local tabs that are not sessions are not saved.
workspaces-name = Workspace name
workspaces-save = Save open tabs
workspaces-open = Open
workspaces-item = { $name } ({ $count })
data-title = Import / export
data-exported = Saved to { $path }
sftp-terminal = SFTP terminal
sftp-open = SFTP files
sftp-connecting = Connecting…
sftp-connection-closed = The SFTP connection closed. Open the session in a terminal once to accept the host key or type the password, or store it in the session.
sftp-mkdir = New folder
sftp-upload = Upload…
sftp-hidden = Show hidden files
sftp-download = Download
sftp-rename = Rename
sftp-chmod = Permissions
sftp-rename-label = New name for “{ $name }”
sftp-mkdir-label = Folder name
sftp-chmod-label = Mode for “{ $name }” (now { $mode }), e.g. 644
sftp-invalid-name = Enter a name without “/”
sftp-invalid-mode = Enter an octal mode such as 644 or 0755
sftp-queued = queued
sftp-uploading = uploading { $size }
sftp-done = done
sftp-cancelled = cancelled
sftp-clear = Clear finished
broadcast-title = Broadcast
broadcast-connected = { $count } available
broadcast-selected = { $count } selected
broadcast-search = Search terminals...
broadcast-no-match = No terminal found
broadcast-section-ssh = SSH TERMINALS
broadcast-section-local = LOCAL TERMINALS
broadcast-section-unavailable = UNAVAILABLE
broadcast-target-details = { $address } · pane { $pane }, tab { $tab }
broadcast-empty-title = No terminal available
broadcast-empty-body = Open terminals in tabs or panes, then choose here which ones receive the command.
broadcast-select-others = Mark SSH without PROD
broadcast-select-others-short = SSH, no PROD
broadcast-select-others-tooltip = Selects connected SSH terminals without the PROD tag. Local ones are marked one by one. A missing tag does not mean the environment is safe.
broadcast-clear = Clear
broadcast-history = Sent commands
broadcast-history-short = Sent
broadcast-hide = Hide panel (keeps draft and destinations)
broadcast-no-targets = No destination selected. Mark terminals in the side panel to send a command.
broadcast-targets = { $count ->
    [one] 1 terminal selected
   *[other] { $count } terminals selected
}
broadcast-production-count = { $count } PROD
broadcast-local-count = { $count } local
broadcast-busy = A program is running: it will get the command
broadcast-busy-title = Send while a program is running?
broadcast-mixed-title = Send to this computer too?
broadcast-mixed-warning = There are local terminals among the destinations: the command will run on this computer as well.
broadcast-placeholder = Type a command...
broadcast-hint = Ctrl+Enter to send
broadcast-send-none = Send command
broadcast-send = { $count ->
    [one] Send to 1 terminal
   *[other] Send to { $count } terminals
}
broadcast-removed = No longer a destination, session ended: { $names }
broadcast-review-cancelled = Not sent, session ended: { $names }. Nothing was sent.
broadcast-review-changed = Not sent: the destinations changed during the review.
broadcast-last = LAST COMMAND
broadcast-total-queued = { $count } queued
broadcast-total-failed = { $count } failed
broadcast-total-skipped = { $count } skipped
broadcast-queued = Queued
broadcast-failed = Not sent
broadcast-skipped = Skipped
broadcast-confirm-title = Send command to production?
broadcast-confirm-body = The command will be sent to { $count ->
    [one] 1 production terminal.
   *[other] { $count } terminals, { $production } of them production.
}
broadcast-confirm-targets = DESTINATIONS
broadcast-confirm-note = Review the command and make sure every terminal is in the right context.
broadcast-confirm = Confirm and send
broadcast-ssh-title = Send command to SSH servers?
broadcast-remember = Remember my decision for these terminals
broadcast-remember-tooltip = Until Termora is closed. Production, reconnections and other terminals still ask for confirmation.
broadcast-remembered = Sent without asking.
broadcast-ask-again = Ask again
broadcast-context = Make sure the selected terminals are ready to receive commands.
broadcast-context-short = Terminals ready? · Ctrl+Enter sends
broadcast-locate = Locate terminal
broadcast-production-tag = Marked as production
broadcast-review = Review destinations
broadcast-review-title = The destinations changed. Send anyway?
broadcast-review-body = The command will be sent to { $count ->
    [one] 1 terminal.
   *[other] { $count } terminals.
}
density = Interface density
density-description = Spacing of panels, lists and dialogs. The terminal grid is not affected.
density-compact = Compact
density-standard = Standard
density-spacious = Spacious
sessions-production-marker = production
ssh-invalid-host = The host must be a host name, IP address or ssh_config alias without spaces
ssh-invalid-user = The user name cannot start with "-" or contain spaces
ssh-invalid-port = The port must be between 1 and 65535
ssh-invalid-identity = The identity file path is invalid
tunnel-invalid-port = "{ $value }" is not a port (1-65535)
tunnel-invalid-fields = "{ $spec }" has the wrong number of fields
tunnel-invalid-host = "{ $host }" is not a valid destination host
tunnel-duplicate-port = Port { $port } is used by two tunnels
tunnel-invalid-address = "{ $address }" is not a valid address
tunnel-kind-local = Local (-L)
tunnel-kind-remote = Remote (-R)
tunnel-kind-dynamic = Dynamic (-D)
tunnel-listen-local = Listens on your computer
tunnel-listen-remote = Listens on the SSH server
tunnel-target-via-server = Destination reached by the SSH server
tunnel-target-via-local = Destination reached by your computer
tunnel-socks = SOCKS4/5 proxy
tunnel-explain-local = Reach a remote service through a port on your computer.
tunnel-explain-remote = Offer a local service through a port on the SSH server.
tunnel-explain-dynamic = Use the SSH server as a SOCKS4/5 proxy.
tunnel-error-port-busy = Local port in use.
tunnel-error-port-busy-at = Local port in use: { $address } is already taken.
tunnel-error-remote = The remote forwarding could not be set up.
tunnel-error-auth = SSH authentication failed.
tunnel-error-refused = The server refused the connection.
tunnel-error-timeout = The connection timed out.
tunnel-error-resolve = The server could not be found.
tunnel-error-host-key = The server's identity could not be verified.
tunnel-error-unknown = The SSH tunnels could not be started.
status-tunnels = { $count ->
        [one] 1 active tunnel
       *[other] { $count } active tunnels
    }
status-tunnels-groups = { $count } tunnels · { $groups } sessions
status-tunnels-tooltip = SSH forwardings confirmed active. Click to manage.
exit-tunnels-title = Quit Termora?
exit-tunnels-body = SSH tunnels are running. Quitting ends all of their forwardings.
exit-tunnels-confirm = Quit anyway
ssh-invalid-jump = Invalid jump host "{ $hop }": use [user@]host[:port], separated by commas
ssh-invalid-seconds = Keepalive and timeout must be between 1 and { $max } seconds
sftp-up = Parent folder
sftp-refresh = Refresh
files-title = Files
files-empty = Click Files to browse the files of the active terminal. In an SSH tab, connect first.
files-local = Local files
files-this-computer = This computer
files-open = Open
files-copy-path = Copy path
files-terminal-folder = Go to the terminal's folder
files-terminal-unknown = Could not tell which folder the terminal is in.
files-hide = Hide panel
files-close = Close files
files-docked-local = The files of this computer are open in the file manager (Ctrl+Shift+E shows or hides it).
files-delete-file-title = Delete file?
files-delete-dir-title = Delete folder?
files-delete-file-note = The file is removed permanently from this computer, without going to the trash.
files-delete-dir-note = The folder is removed from this computer; only empty folders can be deleted.
sessions-new-session-tooltip = New session
sessions-new-folder-tooltip = New folder
sessions-production-badge = PROD
sessions-connected-marker = Connected
activity-settings = Settings
sessions-production-badge-short = P
status-connected = Connected
status-connecting = Connecting…
status-unverified = Running (state not observable)
status-failed = Connection failed
status-lost = Connection lost
status-closed = Disconnected
status-local = Local terminal
status-this-computer = This computer
status-cpu = CPU: { $value }%
status-memory = Memory: { $value }%
status-disk = Disk: { $value }%
status-connected-in = Connected in { $ms } ms
status-broadcast = { $count ->
    [one] Broadcast · 1 destination
   *[other] Broadcast · { $count } destinations
}
status-broadcast-tooltip = Terminals selected for broadcast. Click to open the panel.
editor-general = General
editor-server = SSH server
editor-auth-method = Method
editor-connection = Connection
editor-tunnels = SSH tunnels
editor-port = Port
editor-browse = Browse…
editor-discard-question = Discard unsaved changes?
editor-discard = Discard
editor-keep-editing = Keep editing
editor-organization = Organization
editor-protocol-local = Local terminal
editor-protocol-ssh = SSH
editor-host = Host
editor-user = User
editor-command = Command
editor-identity-file = Private key
editor-jump = Jump hosts
editor-keepalive = Keepalive (s)
editor-timeout = Connection timeout (s)
editor-tags = Tags
editor-favorite = Add to favorites
editor-host-placeholder = name, IP or ssh_config alias
editor-user-placeholder = e.g. root
editor-identity-placeholder = OpenSSH default (~/.ssh)
editor-openssh-decides = set by OpenSSH when connecting
editor-inherited = Inherited from OpenSSH
editor-overridden = Set in Termora (in OpenSSH: { $value })
editor-linked = SSH · linked to OpenSSH
editor-alias = Alias in ~/.ssh/config
editor-alias-server = Alias in ~/.ssh/config · server { $server }
editor-alias-missing = This alias is no longer in ~/.ssh/config: the user, port and key that came from it will not be used.
editor-openssh-others = Also applies to this server, from ~/.ssh/config: { $options }. Termora does not edit these options.
editor-secret-saved = Saved in the keyring
editor-secret-show = Show
editor-secret-hide = Hide
editor-secret-none = No saved credential
editor-secret-removing = Will be removed when saved
editor-secret-add = Add…
editor-secret-undo = Undo
editor-command-placeholder = default shell
editor-directory-placeholder = home directory
editor-jump-placeholder = user@host:port, separated by commas
editor-optional = optional
editor-tags-placeholder = separated by commas
editor-secret-any = Authentication credential (password or key passphrase)
editor-secret-password = Password
editor-secret-passphrase = Private key passphrase
editor-secret-replace = Change…
editor-secret-remove = Remove
editor-secret-keyring = Stored in the system keyring, never in Termora's files.
ssh-close-terminal = Close terminal
editor-saving = Saving…
sftp-hide = Hide panel (transfers continue)
sftp-disconnect = Disconnect
sftp-state-error = Error
sftp-edit-path = Type a path
sftp-hide-hidden = Hide hidden files
sftp-empty = Empty folder
sftp-download-to = Download to…
sftp-transfers = Transfers
sftp-transfers-pending = { $count } in progress
sftp-busy = Transfers to { $name } are still running; wait or cancel them first.
files-docked = Files of { $name } are open in the file manager (Ctrl+Shift+E shows or hides it).
status-transfers = { $count ->
    [one] 1 transfer · { $server }
   *[other] { $count } transfers · { $server }
}
sftp-name-exists = "{ $name }" already exists here; choose another name
sftp-disconnect-body = { $count ->
    [one] Disconnecting cancels 1 transfer in progress.
   *[other] Disconnecting cancels { $count } transfers in progress.
}
sftp-disconnect-tooltip = Disconnect SFTP
sftp-delete-file-title = Delete remote file?
sftp-delete-dir-title = Delete remote folder?
sftp-delete-file-note = The file is removed permanently from the remote server.
sftp-delete-dir-note = The folder is removed from the remote server; only empty folders can be deleted.
sftp-delete-file-action = Delete file
sftp-delete-dir-action = Delete folder
sftp-remote-files = Remote files
sftp-column-name = Name
sftp-column-size = Size
sftp-cancel-transfer = Cancel transfer
files-maximize = Maximize
files-restore = Restore size
sftp-no-transfers = No transfers yet
sftp-column-modified = Modified
sftp-column-permissions = Permissions
sftp-column-owner = Owner
sftp-column-group = Group
sftp-no-match = No file matches the filter
sftp-filter = Filter files…
sftp-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
files-position = File manager on the right
files-position-description = Compact list beside the terminal instead of a table below it
sftp-items-filtered = { $count } of { $total } items

commands-title = Commands
commands-new = New command
commands-new-folder = New folder
commands-search = Search commands...
commands-all = ALL COMMANDS
commands-no-match = No command found
commands-prepare-terminal = Prepare for terminal
commands-prepare-broadcast = Prepare broadcast
commands-copy = Copy command
commands-copy-short = Copy
commands-edit-short = Edit
commands-favorite = Add to favorites
commands-move = Move to…
commands-move-title = Move command
commands-move-confirm = Move
commands-none-selected = Select a command in the side panel.
commands-root = No folder
commands-edit-title = Edit command
commands-command = Command
commands-command-placeholder = One line, as typed in the terminal
commands-storage-note = Saving does not run the command. The library stays on this computer and is not a vault: do not include passwords, tokens or other credentials.
commands-problem-name = Names are limited to { $limit } characters.
commands-problem-description = Descriptions are limited to { $limit } characters.
commands-problem-taken = This folder already has an item with this name.
commands-gone = The command no longer exists.
commands-delete-title = Delete command?
commands-delete-body = “{ $name }” will be removed from the library. This cannot be undone.
commands-delete-folder-title = Delete folder?
commands-empty-title = No saved command
commands-empty-body = Keep the commands you use often. They are reviewed in the composer before anything is sent.
commands-add-examples = Add examples
commands-add-examples-tooltip = Creates three folders with query commands. Review before using: output may contain sensitive data.
commands-example-linux = Linux diagnostics
commands-example-uptime = Server uptime
commands-example-disk = Disk space
commands-example-memory = Memory usage
commands-example-hostname = Identify server
commands-example-processes = Running processes
commands-example-pods = List pods
commands-example-nodes = List nodes
commands-example-network = Network
commands-example-addresses = Network addresses
commands-example-ports = Listening ports
command-problem-empty = Type a command.
command-problem-lines = Only one line at a time is accepted. Remove the line breaks.
command-problem-control = The text contains control characters or tabs. Remove them to continue.
command-problem-invisible = The text contains invisible characters that change how it reads. Remove them to continue.
command-problem-long = The command exceeds the 4095 bytes of a terminal line.
composer-single = Destination:
composer-single-fixed = Fixed destination:
composer-single-unavailable = { $name } is not available. Nothing will be sent.
composer-local-terminal = Local terminal
composer-use-broadcast = Use broadcast
composer-use-broadcast-tooltip = Sends to the terminals you mark in the side panel
composer-replace-title = Replace the draft?
composer-replace-body = The composer already has a command that was not sent. It will be replaced by:
composer-replace-keep = Keep draft
composer-replace-confirm = Replace
commands-count = { $count ->
    [one] 1 command
   *[other] { $count } commands
}
commands-folder-count = { $count ->
    [one] 1 folder
   *[other] { $count } folders
}
commands-delete-folder-body = { $count ->
    [0] The folder “{ $name }” will be deleted. This cannot be undone.
    [one] The folder “{ $name }” and 1 command inside it will be deleted. This cannot be undone.
   *[other] The folder “{ $name }” and { $count } commands inside it will be deleted. This cannot be undone.
}
composer-send = Send to { $name }
composer-context = Make sure the terminal is ready to receive commands.
composer-tab = Send command

history-tab-connections = Connections
history-tab-commands = Commands
history-search = Search sends...
history-filter-destination = Destination
history-filter-outcome = Result
history-today = Today
history-yesterday = Yesterday
history-commands-empty = No command in the history.
history-no-match = No send found.
history-more = Show more
history-count-filtered = { $shown } of { $count } entries
history-clear-commands = Clear command history…
history-clear-action = Clear…
history-prepare = Prepare new send
history-save = Save to commands
history-back = Show all sends
history-single = Single terminal
history-note = Queued does not confirm that the command was delivered or run in the terminal.
history-delete-title = Delete entry?
history-delete-body = “{ $command }” will be removed from the history. This cannot be undone.
history-clear-title = Clear command history?
history-offer = Recording is off. When on, it keeps the commands sent from the composer on this computer, as plain text. Termora does not record what you type directly in a terminal; the shell may keep its own history.
history-enable = Turn recording on
history-not-recorded = Command not recorded
history-error = The history could not be accessed: { $error }
composer-unrecorded = Do not record this send
composer-unrecorded-tooltip = Use it for commands with passwords, tokens or other sensitive data
composer-use-active = Use active terminal
composer-use-active-tooltip = Sends only to the terminal in focus now
settings-history = Command history
settings-history-record = Save command history
settings-history-record-description = Keeps the commands sent from the composer on this computer, as plain text. It is not a credential vault.
settings-history-days = Keep for
settings-history-days-description = Older entries are removed when Termora opens and on every send.
settings-history-days-value = { $days } days
settings-history-entries = Entry limit
settings-history-clear = Clear command history
settings-history-clear-description = Does not affect sessions, connections or saved commands.
history-count = { $count ->
    [one] 1 entry
   *[other] { $count } entries
}
history-destinations = { $count ->
    [one] 1 destination
   *[other] { $count } destinations
}
history-removed = { $count ->
    [one] 1 entry removed.
   *[other] { $count } entries removed.
}
history-clear-body = { $count ->
    [0] There are no entries to remove.
    [one] 1 entry will be removed. Sessions, connections and saved commands are not affected. Backups are not changed.
   *[other] { $count } entries will be removed. Sessions, connections and saved commands are not affected. Backups are not changed.
}
history-clear-filters = Clear filters
history-original = Original destinations
history-date = { $year }-{ $month }-{ $day }

# Consolidation
find-clear = Clear search
find-close = Close search
shortcut-remove = Remove shortcut
profile-remove = Remove profile
color-scheme-options = Color scheme options
expand = Expand
collapse = Collapse
password-delete = Delete password
password-delete-ask = Delete “{ $name }”?
sessions-delete-anyway = Delete anyway
sessions-delete-secret-kept = The password could not be removed from the keyring: { $error }

    Cancel to try again later. Deleting anyway leaves the password in the keyring, without a session that uses it.
sftp-pick-stale = Nothing was transferred: the folder or server changed while files were being chosen.
exit-transfers-body = { $count ->
    [one] A file transfer is
   *[other] { $count } file transfers are
} still running. Quitting now cancels what is left and may leave incomplete temporary files at the destination.
sessions-db-error = Could not open your sessions
sessions-db-hint = The file was not changed. Terminals keep working; new sessions cannot be saved until it opens.
reconnect-changed-title = Connect to a different destination?
reconnect-changed-body = This session was edited since the tab was opened.

    Before: { $from }
    Now: { $to }
reconnect-changed-confirm = Connect

# Settings dialog
history-clear-connections = Clear connection history…
history-clear-connections-title = Clear connection history?
history-clear-connections-body = All { $count } records will be removed. Sessions, saved commands and open connections are not affected. This cannot be undone.
history-killed = Ended by force
history-no-connection = No connection found.
history-reopen = Click to connect again.
history-search-connections = Search connections...
settings-back = Back
settings-behavior = Behavior
settings-choose = Choose…
settings-close = Close
settings-saved = Changes are saved automatically
settings-downloads = Download folder
settings-downloads-default = Downloads folder of your user
settings-downloads-description = Default place to save received files.
settings-downloads-missing = This folder does not exist. Downloads stay blocked until another one is chosen.
settings-file-manager = File manager
settings-focus-follow-description = Moves keyboard focus to the split under the pointer.
settings-interface = Interface
settings-manage = Manage…
settings-manage-schemes = Manage color schemes…
settings-page-advanced = Advanced
settings-page-advanced-description = Profiles, font details and default values.
settings-page-appearance = Appearance
settings-page-appearance-description = Interface theme and terminal colors.
settings-page-files = SFTP files
settings-page-files-description = File manager and transfers.
settings-page-privacy = Privacy
settings-page-privacy-description = What Termora records on this computer.
settings-page-shortcuts = Shortcuts
settings-page-shortcuts-description = Key combinations of the application.
settings-page-ssh = SSH connections
settings-page-ssh-description = Tunnels and saved passwords.
settings-page-terminal = Terminal
settings-page-terminal-description = Font, scrollback and splits.
settings-parallel = Simultaneous transfers
settings-parallel-description = Most SFTP transfers running at the same time.
settings-passwords = Saved passwords
settings-passwords-description = Kept in the system keyring.
settings-privacy-note = Connection history is separate: it keeps the last 1,000 connections and is cleared in the History view.
settings-profiles = Terminal profiles
settings-profiles-description = Command, folder and colors of new tabs.
settings-graphics = Graphics
settings-use-gpu = Use the graphics card
settings-use-gpu-description = Keeps the interface fast. Turn off only if Termora freezes or closes by itself because of a graphics driver failure. Takes effect the next time it is opened.
settings-restore = Default values
settings-restore-preferences = Restore default preferences
settings-restore-action = Restore…
settings-restore-confirm = Restore preferences
settings-restore-description = Appearance, terminal, connections and files. Your data is not deleted.
settings-restore-title = Restore default preferences?
settings-restore-body = Appearance, terminal, connection and file preferences go back to Termora's original values. Your sessions, passwords, saved commands, profiles and histories are not deleted. Shortcuts and privacy preferences do not change.
settings-scrollback = Scrollback
settings-scrollback-description = Most lines kept by each new terminal. Larger values use more memory.
settings-scrollback-value = { $lines } lines
settings-seconds = { $seconds } seconds
settings-shortcut-search = Search action or key combination...
settings-shortcuts-fixed = Fixed shortcuts
settings-shortcuts-fixed-note = Fixed shortcuts cannot be changed or assigned to another action.
settings-shortcuts-none = No shortcut found.
settings-shortcuts-restore = Restore shortcuts
settings-shortcuts-restore-title = Restore all shortcuts?
settings-shortcuts-restore-body = Every customized key combination goes back to its default. Other preferences do not change.
settings-ssh-note = Address, authentication and connect timeout belong to each session. Forwards are managed in the Tunnels view.
theme-colors = Use the theme colors
theme-colors-description = The terminal follows the chosen theme. Turn off to use another color scheme.
settings-terminal-colors = Terminal colors
settings-transfers = Transfers
settings-tunnel-timeout = Extra time to start tunnels
settings-tunnel-timeout-description = Extra time to wait for SSH forwards to be confirmed.
settings-use-default = Use default
sftp-download-dir-missing = The download folder { $path } does not exist. Choose another one in Settings → SFTP files.
shortcut-context-composer = In the command composer
shortcut-context-global = In the whole application
shortcut-context-lists = In lists
shortcut-fixed-actions = Actions of the selected item
shortcut-fixed-cancel = Cancel or close
shortcut-fixed-files = Show SFTP files
shortcut-fixed-move = Move the selection
shortcut-fixed-open = Open the selected item
shortcut-fixed-rename = Rename the selected item
shortcut-fixed-send = Send the command
shortcut-refused-fixed = { $binding } is a fixed shortcut ({ $action }). Press another combination.
shortcut-refused-typing = { $binding } is needed for typing. Use Ctrl, Alt or Super.
settings-profiles-empty = No profile created. New tabs use your default shell.

# Keyring
keyring-waiting = Asking the keyring…
keyring-unavailable = The system keyring could not be accessed.
keyring-refused = Access to the keyring was refused.
keyring-cancelled = Operation cancelled.
keyring-no-collection = The system keyring has no default collection yet.
keyring-not-found = The password is no longer in the keyring.
keyring-exists = There is already a password with this name.
keyring-destination-gone = The original terminal is no longer available. No password was inserted.
keyring-session-changed = The session changed while the keyring was being asked.
keyring-retry = Try again
keyring-skip = Type the password in the terminal
keyring-not-connected = The new connection was not started: { $names }. No password was used. Open connections are not affected.
keyring-not-saved = The last password change was not saved.
passwords-empty = No saved password.
passwords-empty-description = Passwords are stored in the system keyring.

# Resilience
sftp-connection-lost = The SFTP connection ended.
sftp-reconnect = Reconnect
sftp-dropped = The connection ended during the transfer.
sftp-residue = A temporary file may remain on the server.
sftp-cancelling = Cancelling…
sftp-retry = Try again
sftp-source-missing = The local file no longer exists.
sftp-destination-taken = The server did not accept the final name; a file with it may already exist. Nothing was replaced.
sftp-unusable-name = “{ $name }” has characters that SFTP cannot handle.
tunnel-error-host-key-new = The identity of the SSH server is not known yet. Verify it before trying again.
tunnel-error-host-key-changed = The identification key of the SSH server changed. Verify the server's identity before trying again.
tunnel-error-jump = The connection through the intermediate server could not be made.
sftp-not-started = Not started: the connection ended.
session-log-start = Log session…
session-log-stop = Stop session log
session-log-folder = Open log folder
session-log-save = Save session log as
session-log-on = Logging
session-log-saved = Log saved: { $file }
session-log-saved-tooltip =
    { $path }
    Click to open its folder.
session-log-failed = Session log failed
session-log-started = Termora session log started:
session-log-ended = Session log ended:
session-log-overrun = The disk could not keep up with the output.
close-tab-title = Close tab?
close-tab-connected = “{ $name }” has an active SSH connection. Closing the tab disconnects it.
close-tab-running = A program is still running in “{ $name }”. Closing the tab ends it.
close-tab-transfers = { $count ->
    [one] A file transfer is
   *[other] { $count } file transfers are
} still running and will be cancelled.
exit-connections-body = { $count ->
    [one] There is an active SSH connection. Leaving disconnects it.
   *[other] There are { $count } active SSH connections. Leaving disconnects all of them.
}
exit-programs-body = { $count ->
    [one] A program is running in a local terminal and will be ended.
   *[other] Programs are running in { $count } local terminals and will be ended.
}
session-log-toggle = Start or stop session log…
session-log-not-plain = Not a plain file.
sftp-session-moved = The session now leads to another server than this tab is connected to. Reconnect the tab, or open the session in a new one.
paste-title = { $count ->
    [one] Paste a line with a line break?
   *[other] Paste { $count } lines?
}
paste-production = This is a production server. Check the commands before pasting.
paste-stop-asking = Do not ask again, except on production
paste-confirm = Confirm pasting several lines
paste-confirm-description = Shows the text first. Production sessions always ask.
data-help = Bring your sessions from another program, or keep a backup.
data-import-from = Import sessions
data-export-title = Export
data-openssh-about = Links to ~/.ssh/config
data-zash-about = The sessions.json file
data-securecrt-about = The Sessions folder
data-termora-source = Termora backup
data-termora-about = A JSON file
data-export = Export backup
data-export-about = Saves the sessions to a JSON file
data-passwords = Imported passwords are kept in the system keyring. In a backup, they are always encrypted with a password you choose.
data-exported-passwords = { $count ->
    [one] With { $count } encrypted password.
   *[other] With { $count } encrypted passwords.
}
data-exported-missing = Passwords that were no longer in the keyring: { $names }
data-open-folder = Open folder
data-export-failed = The backup could not be saved.
data-export-empty = There are no sessions to export.
data-export-contents = { $count ->
    [one] 1 session, with its connection settings, tags and tunnels.
   *[other] { $count } sessions, with their connection settings, tags and tunnels.
}
data-export-folders = { $count ->
    [one] The folder it is organized in.
   *[other] The { $count } folders they are organized in.
}
data-export-passwords = { $count ->
    [one] Include the saved password of { $count } session
   *[other] Include the saved passwords of { $count } sessions
}
data-export-passwords-menu = { $count ->
    [one] Include the password of the Passwords menu
   *[other] Include the { $count } passwords of the Passwords menu
}
data-export-passwords-both = Include the saved passwords: { $sessions } from sessions and { $menu } from the Passwords menu
data-export-passphrase = Backup password
data-export-repeat = Repeat the backup password
data-export-passphrase-about = The passwords are encrypted, and only this password opens them when restoring. It is not stored: if it is forgotten, only the sessions can be restored.
data-export-short = Use at least { $count } characters.
data-export-mismatch = The two backup passwords are different.
data-export-writing = Saving the backup…
data-export-not-closed = The passwords could not be encrypted.
data-export-without = Not included: saved commands, workspaces, history and preferences.
data-export-warning = The file describes your servers. Keep it in a safe place.
data-export-go = Save backup…
import-title = Import sessions
import-reading = Reading sessions…
import-new = { $count ->
    [one] { $count } new
   *[other] { $count } new
}
import-duplicates = { $count ->
    [one] { $count } already exists
   *[other] { $count } already exist
}
import-skipped = { $count ->
    [one] { $count } skipped
   *[other] { $count } skipped
}
import-select-shown = Select all results
import-more = … and { $count } more; use the search to find them.
import-selected = { $count ->
    [one] { $count } selected
   *[other] { $count } selected
}
import-exists = Already exists
import-skipped-title = { $count ->
    [one] { $count } item cannot be imported
   *[other] { $count } items cannot be imported
}
import-safe = They go to a new folder. Existing sessions are not changed, and passwords are not imported.
import-safe-passwords = They go to a new folder. Existing sessions are not changed, and passwords are only kept in the system keyring.
import-go-passwords = Import only the passwords
import-only-passwords = This backup has no sessions, only passwords.
import-named-kept = { $count ->
    [one] { $count } password of the Passwords menu in the system keyring.
   *[other] { $count } passwords of the Passwords menu in the system keyring.
}
import-named-different = Already in the Passwords menu with another password, and not replaced: { $names }
import-named-none = This backup has no passwords of the Passwords menu. Nothing was imported.
import-passwords = Import the passwords too
import-with-password = with password
import-password-unsupported = password in a format that cannot be read
import-passphrase = { $source } passphrase
import-passphrase-wrong = This passphrase does not open the passwords. Correct it or uncheck the passwords. Nothing was imported.
import-backup-passphrase-wrong = This is not the password of this backup. Correct it or uncheck the passwords. Nothing was imported.
import-passwords-keeping = Saving the passwords in the keyring…
import-passwords-kept = { $count ->
    [one] { $count } password saved in the system keyring.
   *[other] { $count } passwords saved in the system keyring.
}
import-passwords-left = { $count ->
    [one] { $count } password was not saved.
   *[other] { $count } passwords were not saved.
}
import-passwords-unread = Passwords that could not be read: { $names }
import-go = { $count ->
    [one] Import { $count } session
   *[other] Import { $count } sessions
}
import-writing = Importing…
import-nothing = No sessions were found there.
import-nothing-valid = No valid session was found there.
import-all-known = All of these sessions already exist in Termora.
import-changed = Your sessions changed while this was open. Check the selection again.
import-failed = The import failed. No session was added.
import-done = Import finished
import-done-count = { $count ->
    [one] { $count } session imported.
   *[other] { $count } sessions imported.
}
import-done-folder = Folder: { $folder }
import-done-duplicates = { $count ->
    [one] { $count } session that already existed was left out.
   *[other] { $count } sessions that already existed were left out.
}
import-done-safe = No existing session was changed.
import-reveal = Show imported sessions
import-missing = File not found: { $path }
import-denied = No permission to read this file.
import-unreadable = This file could not be read.
import-not-termora = This is not a Termora backup.
import-not-zash = This is not a Zashterminal sessions file.
import-newer = This backup was made by a newer Termora (format { $version }).
import-unsupported = sessions of type { $kind } are not supported
import-pattern = a pattern, not a server
import-match = these blocks are not imported
import-include = included files are not read
import-no-host = no server address
paste-cut = Only the start is shown. The text has { $chars } characters.
paste-show-all = Show everything
