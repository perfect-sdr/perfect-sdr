# Radios

One file for each radio, or for a family of radios. A new model needs a file here and its name in `list.rs`, and no code. Users can put files of their own into the folder `radios` beside their settings; a file there with the same name takes the place of one from here.

A file for a model usually only says what differs from its family:

```toml
base = "icom-modern"
name = "IC-705"
address = 0xA4

[modes]
WFM = "06 00"
```

## The radio

| Key | Meaning |
|---|---|
| `base` | The file everything else comes from |
| `without` | Items of the base this radio lacks, also `"morse"`, `"scope"` and `"sound"` |
| `only_these_modes` | Forget the modes of the base |
| `name`, `maker` | As they are shown |
| `protocol` | `"civ"` for Icom CI-V, `"text"` for commands of letters, `"five"` for five bytes, `"nothing"` for a cable that only keys |
| `family`, `answers` | A family asks which model it is: by its address with CI-V, otherwise by what it answers to `check` |
| `end`, `refuse` | What ends a command, and what an answer begins with that means no |
| `address` | On the CI-V bus |
| `baud`, `two_stop_bits`, `flow`, `ready` | The serial port: speeds to try, stop bits, hardware flow control, RTS on |
| `dtr` | The same for DTR |
| `pause` | How long it needs after a command, in ms |
| `wake` | How long it needs to wake up before it can be told to switch on, in ms |
| `step` | The smallest step of its frequency, in Hz |
| `port`, `login` | Its own network port, and whether that asks for a user as Kenwood does |
| `check` | A harmless question every such radio answers |
| `begin` | Told once after connecting |
| `leave` | Told at the end, for example to give its knobs back |
| `gap` | How long it wants to wait between two bytes, in ms |
| `echo` | It repeats every command before it answers |
| `confirm` | It repeats a command and does it after it was told this |
| `accept` | With what its answer to a command begins that it has taken |
| `hold` | It stops transmitting unless it is keyed again and again |
| `receiver` | It cannot transmit |
| `keyed_by_wire` | No command keys it, that takes a cable or its own microphone |
| `transmits` | With what every command begins that makes it transmit. With `"five"`: with what it ends. Without permission to transmit such a command is never sent, so leave none out |

`[modes]` gives each name its code. A code can have several parts with blanks between them, one for each place in the command. The part `-` is not sent and fits everything. `[heard_modes]` gives them the codes of an answer, if those are not the ones of the command.

`[whole]` is for a radio that takes several things only together. `set` is that command, with a place for each, and `parts` are the items that fill the places after the frequency, with the code that counts until one is set.

Some radios send and take their sound over the same cable. `[sound]` says how: `on` and `off` switch the sound of the radio, `begins` is what
comes before its samples, `key` makes it transmit what follows and `release` ends that, `rates` are the samples in a second it may have and
`send_rate` those it wants. A sample is one byte, 128 is silence, and a semicolon ends them.

## The items

`[item.NAME]` is something that can be read or set. The names that mean the same for every radio, with their labels and units, are in `KNOWN` in `definition.rs`. Any other name needs a `label` and a `kind`: `frequency`, `level`, `meter`, `switch`, `choice` or `action`.

| Key | Meaning |
|---|---|
| `ask`, `answer` | The question and what the answer looks like, or a list of each |
| `set` | The command. `on` and `off` instead of it for a switch |
| `on_data` | For `ptt`: takes the sound of the computer |
| `table` | Pairs of what the radio says and what it means. Between them it goes in straight lines |
| `range` | The same numbers here and there, from the lowest to the highest |
| `scale`, `heard_scale` | What one step of the radio is worth, the second one for its answers if they count differently |
| `toggle` | Turns a switch round, for a radio without commands for on and off |
| `heard` | What the radio says and what that means, if those are not the codes of the command |
| `takes` | An action that needs the value of this item, such as the number of the memory |
| `codes`, `options` | The two codes of a switch, and names and codes of a choice |
| `when` | `"receiving"` or `"sending"`, for a meter that only says something then, or a control that is only told then |
| `sends` | Switching it on can make the radio transmit |
| `above`, `below` | Instead of `set` for a value above and one below 0, which is filled in without its sign |
| `back` | Told after everything else, also when the radio did not take that |
| `of`, `by` | An action that changes another item by so much |
| `other_modes`, `other_table` | Another table for the modes that begin like one of these |
| `with_mode` | The code of the mode comes first when it is set |

How commands and answers are written, with places such as `{n:11}`, is explained at the top of `pattern.rs`.

`[morse]` has `send`, `size` (characters in one command), `ask` and `answer` (code 0: there is room), and `stop`. `[scope]` has the commands `on` and `off` for the radio's own spectrum, the value of the `highest` signal and the `range` in dB. `on_serial` and `off_serial` are for the serial port if they differ there, and `sub` says that the second receiver has a spectrum too.

`[menu]` has `ask`, `answer` and `set` for the settings in the radio's own menu, with places for the number and the value `{v}`, and `list` for a file with their names in `src/menus`.
