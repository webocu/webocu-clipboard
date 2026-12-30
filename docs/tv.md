# On the TV

Bind the TV once; root's password is asked for and kept with it:

```sh
make tv-add TV=<ip>              # [TV_NAME=tv] [TV_USER=root] [TV_PORT=22]; it ends with a test login
make tv-info                     # every TV target uses the bound TV from now on
```

The binding is an ares-setup-device profile in this project's own Docker volume,
`webocu-clipboard-home`, which only the TV targets mount. `make tv-list` shows the bound TVs without
their passwords; `make tv-remove [TV_NAME=…]` forgets one, and `make purge` removes the volume.
`TV=<ip>` with `TV_PASS=…` works without a binding; the password goes to sshpass through the
environment.

`tv-fixtures`, `tv-info`, `tv-log` and `tv-state` only read. The other targets change the TV.

| Target | What it does |
|---|---|
| `make tv-add TV=<ip>`, `make tv-list`, `make tv-remove` | the bound TV (see above) |
| `make tv-info` | read only: firmware, fonts, libraries, jail, the app manager's config |
| `make tv-state` | read only: the foreground app, the power state, the app's memory |
| `make tv-log` | read only: the app's log, `clipboard.log`, the keyboard library's `hook.log` (events and sizes, no text) and the clipboard's size |
| `make deploy` | builds, installs and launches the ipk |
| `make tv-launch`, `make tv-close`, `make tv-install`, `make tv-uninstall` | the app on the TV |
| `make tv-shot`, `make tv-key K=DOWN` | a screenshot into `build/tv.jpg` (it writes a file in the TV's `/tmp`), or a remote key press |

By hand, as root on the TV (`APP=/media/developer/apps/usr/palm/applications/webocu.clipboard`):

```sh
sh $APP/scripts/clipboard.sh status          # ok buttons=on|off|partial|foreign boot=on|off supported=yes|no
sh $APP/scripts/clipboard.sh buttons on|off  # the keyboard restarts
sh $APP/scripts/clipboard.sh boot on|off
sh $APP/scripts/clipboard.sh clear
```

`buttons=partial` is a change that failed half way; `buttons on` puts it right. `foreign` is
something else mounted over the keyboard's files: take that away first, or restart the TV.
