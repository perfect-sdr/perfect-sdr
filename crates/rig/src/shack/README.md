# Devices beside the radio

One file for each antenna tuner, amplifier or antenna switch. A new one needs a file here and its name in `list.rs`, and no code. Users can put files of their own into the folder `devices` beside their settings; a file there with the same name takes the place of one from here.

Only what the maker has published goes in here, with the address of that document in `manual`.

| Key | Meaning |
|---|---|
| `name`, `maker`, `manual` | As they are shown, and where the protocol is described |
| `kind` | `"tuner"`, `"amplifier"` or `"switch"` |
| `baud` | Speeds of the serial port, the usual one first |
| `port` | The usual port in the network, if it has one |
| `frame` | `"spe"`: everything is written in hexadecimal digits and packed with a length and a checksum. Without it: text |
| `wake` | Sent before everything else |
| `pause` | Milliseconds between two commands |

`[[read]]` is a question that is asked again and again. `answer` has names in braces for what is in it, such as `^WS{power} {swr};`. A name takes everything up to the next sign, `{name:1}` takes one sign, and `{_}` does not matter. In a frame there is `bytes` instead: a list of `{ name, at, size, shift, mask }`, counted from the first byte of the content, the lowest byte first.

`[value.NAME]` says how that is shown: `label`, and `unit` with `scale` for a number, or `options` with codes and words. `only` names another value that has to be 1 for this one to mean something, `except` one that has to be 0. `none` is the code that means nothing at all.

`[action.NAME]` is something it can do: `label`, and `send` with one command or several. `{v}` is what was chosen from `choices`, a list of codes and words. `{khz}` is a frequency, `{khz:5}` with that many digits. `bands` gives the code of each band for `{band}`. `answer` is waited for, up to `wait` seconds. `transmits` means that it needs the permission to transmit. The names `operate`, `standby`, `tune`, `antenna`, `band` and `frequency` mean the same for every device.
