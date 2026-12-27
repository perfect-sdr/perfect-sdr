# Award files

Each award is a file. The ones here come with the app. Your own ones go into the folder `awards` beside the settings of the app, with
a name that ends with `.toml`; one with the name of a file here takes its place. The app says what is wrong with a file.

```toml
name = "My grid squares on 2 m"
short = "2 m squares"
about = "Shown above the numbers."
link = "https://example.org/rules"
counts = "grid"
need = 50
levels = [100, 150]
bands = ["2 m"]
confirm = ["card", "LoTW"]
```

`name`, `short` and `counts` are needed, the rest can be left out.

| Name | What it says |
|---|---|
| `counts` | What is collected: `entity` (DXCC), `european` (WAE), `cq_zone`, `itu_zone`, `continent`, `state`, `county`, `grid`, `iota`, `pota`, `sota`, `wwff`, `dok`, `prefix`, `call`, and of your own place `own_pota`, `own_sota`, `own_wwff`, `own_grid` |
| `need`, `levels` | How many the first class needs, and the higher ones |
| `per_band` | `true` counts everything once on each band |
| `each_band` | `true` needs `need` on each of `bands` |
| `band_need` | A table with a number for each band, for awards that are given for each band |
| `bands` | Only these, such as `"20 m"`, `"70 cm"` or `"Satellite"` |
| `modes` | Only these kinds: `"Phone"`, `"CW"`, `"Digital"` |
| `within` | Only stations in these countries, as DXCC numbers |
| `satellites` | `"yes"`, `"no"` or `"only"` |
| `confirm` | What confirms a contact: `"card"`, `"LoTW"`, `"eQSL"`, `"DCL"`. Without it no confirmation is needed |
| `credit` | How the names of its credits begin in the field CREDIT_GRANTED of ADIF |
| `since` | The first day that counts, such as `"1945-11-15"` |
| `contacts`, `per_day` | How many contacts each thing needs, and whether on one day |
| `items` | A table with everything there is and its names; nothing else counts then |
| `numbers` | The same for numbers from 1 to this one |
| `same` | A table of things that count as another one |
| `list` | Where the names are: `"IOTA"`, `"POTA"`, `"SOTA"` or `"WWFF"`, which the app loads when you ask for it |
| `points` | `true` counts the points in that list, once a day for each thing |

Contacts through repeaters on the ground and through the internet never count.
