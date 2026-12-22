cosmic-terminal = COSMIC Terminal
comment = Terminal emulator for the COSMIC desktop
app-name = Termora
app-description = Terminal emulator derived from COSMIC Terminal
menu-about-app = About Termora…
keywords = Command;Shell;Terminal;CLI;
new-terminal = New terminal

# Context Pages

## About
repository = Repository
support = Support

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
appearance = Appearance
theme = Theme
match-desktop = Match desktop
dark = Dark
light = Light
syntax-dark = Color scheme dark
syntax-light = Color scheme light
default-zoom-step = Zoom steps
opacity = Background opacity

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
show-pane-borders = Show pane borders

### Advanced
advanced = Advanced
show-headerbar = Show header
window-header = Window header
show-header-description = Reveal the header from the right-click menu
tab-new-inherit-working-directory = New tabs and windows use current directory
tab-new-inherit-working-directory-description = Open new tabs and windows in the active tab's working directory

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
keyboard-shortcuts = Keyboard shortcuts
menu-keyboard-shortcuts = Keyboard shortcuts...
no-shortcuts = No shortcuts
password-manager = Password manager
paste-primary = Paste primary
replace = Replace
reset-to-default = Reset to default
shortcut-capture-hint = Press the key combination
shortcut-group-clipboard = Clipboard
shortcut-group-other = Other
shortcut-group-tabs = Tabs
shortcut-group-window = Window
shortcut-group-zoom = Zoom
shortcut-replace-body = { $binding } is already assigned to { $existing }. Replace it with { $new_action }?
shortcut-replace-title = Replace shortcut?
tab-activate = Activate tab { $number }
toggle-fullscreen = Toggle fullscreen
type-to-search = Type to search...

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
menu-profiles = Profiles...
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
toggle-sessions = Show/hide sessions panel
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
sessions-command = Command (empty: default shell)
sessions-directory = Working directory
sessions-tags = Tags (comma separated)
sessions-folder = Folder
sessions-top-level = (Top level)
sessions-delete-session-body = Delete the session “{ $name }”? This cannot be undone.
sessions-delete-folder-body = Delete the folder “{ $name }” and { $count ->
    [one] its 1 session
   *[other] its { $count } sessions
}? This cannot be undone.
sessions-protocol = Connection type
sessions-protocol-local = Local shell or command
sessions-protocol-ssh = SSH (OpenSSH)
sessions-host = Host (name, IP or ssh_config alias)
sessions-port = Port (empty: default)
sessions-user = User (empty: default)
sessions-auth = Authentication
sessions-auth-auto = Automatic (agent, keys, password)
sessions-auth-key = Public key only
sessions-auth-password = Password only
sessions-identity-file = Private key file (optional)
sessions-proxy-jump = Jump hosts (user@host:port, comma separated)
sessions-keepalive = Keepalive interval, seconds (optional)
sessions-timeout = Connect timeout, seconds (optional)
sessions-secret = Password or key passphrase (stored in the system keyring)
sessions-secret-stored = A secret is stored in the keyring; type to replace it
sessions-secret-remove = Remove the stored secret
sessions-secret-unavailable = Secure storage is not available in this build
sessions-secret-invalid = The secret cannot contain line breaks
sessions-number-invalid = { $field }: enter a whole number
ssh-connecting = Connecting to { $target }…
ssh-connected = Connected to { $target }
ssh-connected-in = Connected to { $target } in { $ms } ms
ssh-unverified = SSH to { $target } (connection state not observable)
ssh-closed = Session closed
ssh-failed = Could not connect to { $target } (ssh exit code { $code }); see the output above
ssh-lost = Connection to { $target } lost
ssh-killed = ssh was terminated
ssh-reconnect = Reconnect
ssh-close = Close tab
sessions-tunnels = Tunnels: L 8080:host:80, R 9000:localhost:3000, D 1080 (comma separated; listen on 127.0.0.1 unless an address is given)
toggle-broadcast = Broadcast to several terminals
tunnels-title = Tunnels
tunnels-empty = No SSH session has tunnels. Add them in the session editor.
tunnels-stopped = Stopped
tunnels-starting = Starting…
tunnels-running = Running
tunnels-failed = Failed: { $error }
tunnels-ended = The tunnel connection ended
tunnels-exit-error = ssh exited with an error
tunnels-exposed = ⚠ Listens on a non-loopback address: reachable from other machines
tunnels-start = Start tunnels
tunnels-stop = Stop tunnels
history-title = History
history-empty = No connections recorded yet.
history-clear = Clear history
history-closed = closed
history-failed = failed
history-lost = connection lost
history-cancelled = cancelled
workspaces-title = Workspaces
workspaces-help = A workspace reopens, in order, the saved sessions open in tabs now. Splits and local tabs that are not sessions are not saved.
workspaces-name = Workspace name
workspaces-save = Save open tabs
workspaces-open = Open
workspaces-item = { $name } ({ $count })
data-title = Import / export
data-help = Imports go into a new folder and never include passwords. Exports and backups contain settings only; secrets stay in the keyring.
data-import-openssh = ~/.ssh/config
data-import-zash = Zash Terminal (sessions.json)…
data-import-securecrt = SecureCRT (Sessions folder)…
data-import-termora = Termora backup…
data-export = Export / back up…
data-import-from = Import from:
data-imported = Imported { $count ->
    [one] 1 session
   *[other] { $count } sessions
} into “{ $folder }”.
data-exported = Saved to { $path }
sftp-open = Files (SFTP)
sftp-title = SFTP · { $name }
sftp-close = Close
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
sftp-delete-file-body = Delete the remote file “{ $name }”?
sftp-delete-dir-body = Delete the remote folder “{ $name }”? Only empty folders can be deleted.
sftp-invalid-name = Enter a name without “/”
sftp-invalid-mode = Enter an octal mode such as 644 or 0755
sftp-queued = queued
sftp-uploading = uploading { $size }
sftp-done = done
sftp-cancelled = cancelled
sftp-clear = Clear finished
broadcast-all = All
broadcast-none = None
broadcast-pane = This pane
broadcast-placeholder = Command to send to the selected terminals
broadcast-confirm-production = Send to production
broadcast-send = Send to { $count }
broadcast-off = Turn off
broadcast-active = BROADCAST ON → { $count ->
    [one] 1 terminal
   *[other] { $count } terminals
}
broadcast-sent = sent to { $count }
density = Interface density
density-description = Spacing of panels, lists and dialogs. The terminal grid is not affected.
density-compact = Compact
density-standard = Standard
density-spacious = Spacious
sessions-production-marker = production
sessions-tunnels-marker = tunnels on
ssh-invalid-host = The host must be a host name, IP address or ssh_config alias without spaces
ssh-invalid-user = The user name cannot start with "-" or contain spaces
ssh-invalid-port = The port must be between 1 and 65535
ssh-invalid-identity = The identity file path is invalid
tunnel-invalid-port = "{ $value }" is not a port (1-65535)
tunnel-invalid-fields = "{ $spec }" has the wrong number of fields
tunnel-invalid-host = "{ $host }" is not a valid destination host
tunnel-duplicate-port = Port { $port } is used by two tunnels
tunnel-invalid-address = "{ $address }" is not a valid address
tunnel-port-busy = { $address }:{ $port } is already in use ({ $error })
ssh-invalid-jump = Invalid jump host "{ $hop }": use [user@]host[:port], separated by commas
ssh-invalid-seconds = Keepalive and timeout must be between 1 and { $max } seconds
sftp-up = Parent folder
sftp-refresh = Refresh
